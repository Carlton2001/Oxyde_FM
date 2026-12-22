#!/usr/bin/env python3
"""Map every Rust item of the root package to its target workspace crate and
check the references between them against the allowed dependency matrix.

Usage: python scripts/migration/crate_graph.py [--report FILE] [--check]

The textual analysis follows module declarations (with #[path] and cfg),
use trees, re-exports and qualified paths. It does not expand macros or
resolve method calls; a reference that only exists through an expression type
is invisible here and is caught by the compiler during the extraction.
"""
from __future__ import annotations

import argparse
import fnmatch
import re
import subprocess
import sys
import tomllib
from collections import Counter, defaultdict
from dataclasses import dataclass, field
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parents[2]
CONFIG = Path(__file__).with_name("crate-map.toml")
GIT = True

# ---------------------------------------------------------------- lexing


def strip_source(text: str) -> str:
    """Blank comments, strings and char literals, keeping offsets and lines."""
    out = list(text)
    i, n = 0, len(text)

    def blank(a: int, b: int) -> None:
        for k in range(a, min(b, n)):
            if out[k] != "\n":
                out[k] = " "

    while i < n:
        c = text[i]
        if text.startswith("//", i):
            j = text.find("\n", i)
            j = n if j < 0 else j
            blank(i, j)
            i = j
        elif text.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if text.startswith("/*", j):
                    depth += 1
                    j += 2
                elif text.startswith("*/", j):
                    depth -= 1
                    j += 2
                else:
                    j += 1
            blank(i, j)
            i = j
        elif c == "r" and re.match(r'r#*"', text[i:i + 10]) and not (i and (text[i - 1].isalnum() or text[i - 1] == "_")):
            m = re.match(r'r(#*)"', text[i:])
            hashes = m.group(1)
            end = text.find('"' + hashes, i + len(m.group(0)))
            end = n if end < 0 else end + 1 + len(hashes)
            blank(i + 1, end)
            i = end
        elif c == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            # cfg values and function paths given to serde attributes stay readable
            value = text[i + 1:j]
            if value not in CFG_WORDS and not (SERDE_PATH.fullmatch(value) and SERDE_KEY.search(text, max(0, i - 40), i)):
                blank(i + 1, j)
            i = j + 1
        elif c == "'":
            m = re.match(r"'(\\.[^']*|[^'\\])'", text[i:])
            if m:
                blank(i + 1, i + len(m.group(0)) - 1)
                i += len(m.group(0))
            else:
                i += 1
        else:
            i += 1
    return "".join(out)


CFG_WORDS = {"windows", "linux", "macos", "unix"}
# serde resolves the function paths of these keys from the scope of the item,
# so a bare name there designates a sibling item or a use binding
SERDE_KEY = re.compile(r"\b(?:with|serialize_with|deserialize_with|default|skip_serializing_if|getter)\s*=\s*$")
SERDE_PATH = re.compile(r"[A-Za-z_][A-Za-z0-9_]*(?:::[A-Za-z_][A-Za-z0-9_]*)*")
TOKEN = re.compile(r"[A-Za-z_][A-Za-z0-9_]*|::|#!?\[|[{}()\[\];,<>*=!&]|\S")


@dataclass
class Tok:
    text: str
    line: int


def tokenize(clean: str) -> list[Tok]:
    toks, line, last = [], 1, 0
    for m in TOKEN.finditer(clean):
        line += clean.count("\n", last, m.start())
        last = m.start()
        toks.append(Tok(m.group(0), line))
    return toks


# ---------------------------------------------------------------- items


@dataclass
class Attr:
    test: bool = False
    target: str | None = None  # "windows", "linux" or None
    path: str | None = None


@dataclass
class Item:
    kind: str
    name: str
    vis: str
    line: int
    test: bool
    target: str | None
    toks: list[Tok]
    top: str  # name of the enclosing top-level item of the file
    module: "Module"
    header: list[Tok] = field(default_factory=list)


@dataclass
class Module:
    name: str
    file: str
    parent: "Module | None"
    crate: str  # compilation crate: lib, bin:<name>, test:<name>, example:<name>
    test: bool
    target: str | None
    top: str | None  # top-level item in file for inline modules
    children: dict = field(default_factory=dict)
    items: dict = field(default_factory=dict)  # name -> list[Item]
    uses: dict = field(default_factory=dict)  # binding -> (abs path, pub, item)
    variants: dict = field(default_factory=dict)  # binding -> [(abs path, pub, item)] under distinct cfg
    globs: list = field(default_factory=list)  # (abs prefix, pub)
    body: list = field(default_factory=list)  # list[Item]

    def path(self) -> list[str]:
        out, m = [], self
        while m.parent is not None:
            out.append(m.name)
            m = m.parent
        return out[::-1]


def parse_attr(toks: list[Tok], i: int) -> tuple[int, str]:
    """Return the index after the attribute starting at toks[i] and its text."""
    depth, j = 0, i
    while j < len(toks):
        t = toks[j].text
        if t in ("#[", "#![", "["):
            depth += 1
        elif t == "]":
            depth -= 1
            if depth == 0:
                return j + 1, " ".join(x.text for x in toks[i:j + 1])
        j += 1
    return j, ""


def parse_cfg(toks: list[str], i: int):
    """Parse one cfg predicate of space-separated attribute tokens."""
    t = toks[i]
    if t in ("all", "any", "not") and i + 1 < len(toks) and toks[i + 1] == "(":
        i, args = i + 2, []
        while toks[i] != ")":
            node, i = parse_cfg(toks, i)
            args.append(node)
            if toks[i] == ",":
                i += 1
        return (t, args), i + 1
    if i + 1 < len(toks) and toks[i + 1] == "=":
        j, value = i + 2, []
        if j < len(toks) and toks[j] == '"':
            j += 1
            while toks[j] != '"':
                value.append(toks[j])
                j += 1
            j += 1
        return ("kv", t, " ".join(value)), j
    return ("word", t), i + 1


def cfg_leaves(node, out: list) -> list:
    if node[0] in ("all", "any", "not"):
        for n in node[1]:
            cfg_leaves(n, out)
    elif cfg_leaf(node, "windows", False) is None and node not in out:
        out.append(node)
    return out


def cfg_leaf(node, os: str, test: bool):
    """Value of a leaf for one target, None when it does not depend on it."""
    if node[0] == "word":
        return {"test": test, "windows": os == "windows", "unix": os == "linux"}.get(node[1])
    if node[1] == "target_os" and node[2]:
        return os == node[2]
    if node[1] == "target_family" and node[2]:
        return {"windows": "windows", "linux": "unix"}[os] == node[2]
    return None


def cfg_eval(node, os: str, test: bool, unknown: dict) -> bool:
    if node[0] == "all":
        return all(cfg_eval(n, os, test, unknown) for n in node[1])
    if node[0] == "any":
        return any(cfg_eval(n, os, test, unknown) for n in node[1])
    if node[0] == "not":
        return not cfg_eval(node[1][0], os, test, unknown)
    value = cfg_leaf(node, os, test)
    return unknown[node] if value is None else value


OSES = ("windows", "linux")


def cfg_of(attr: str, raw_path: str | None) -> Attr:
    """Evaluate a cfg attribute for Windows and Linux, with and without test.

    Unknown predicates (features, target_env...) may take either value: an
    item is test-only when no assignment activates it outside tests, and
    targets one OS when no assignment activates it on the other.
    """
    a = Attr()
    toks = attr.split()
    if toks[:3] == ["#[", "cfg", "("] and toks[-2:] == [")", "]"]:
        try:
            node, end = parse_cfg(toks[3:-2], 0)
        except IndexError:
            node, end = None, 0
        if node is not None and end == len(toks) - 5:
            leaves = cfg_leaves(node, [])
            active = set()
            for bits in range(1 << len(leaves)):
                unknown = {leaf: bool(bits >> k & 1) for k, leaf in enumerate(leaves)}
                for os in OSES:
                    for test in (False, True):
                        if cfg_eval(node, os, test, unknown):
                            active.add((os, test))
            prod = {os for os, test in active if not test}
            a.test = bool(active) and not prod
            on = prod or {os for os, _ in active}
            if len(on) == 1:
                a.target = next(iter(on))
    if raw_path is not None:
        a.path = raw_path
    return a


BLOCK_KINDS = {"fn", "struct", "enum", "union", "trait", "impl", "mod", "macro_rules"}


def item_end(toks: list[Tok], i: int, kind: str) -> int:
    depth = 0
    j = i
    while j < len(toks):
        t = toks[j].text
        if t in ("(", "[", "{", "#[", "#!["):
            depth += 1
        elif t in (")", "]", "}"):
            depth -= 1
            if depth == 0 and t == "}" and kind in BLOCK_KINDS:
                return j + 1
            if depth < 0:
                return j
        elif t == ";" and depth == 0:
            return j + 1
        j += 1
    return j


def impl_names(header: list[Tok]) -> tuple[list[str], list[str] | None, list[str]]:
    """Return (self type path, trait path or None, other idents) of an impl."""
    toks = [t.text for t in header]
    k = 1
    if k < len(toks) and toks[k] == "<":
        depth = 0
        while k < len(toks):
            if toks[k] == "<":
                depth += 1
            elif toks[k] == ">":
                depth -= 1
                if depth == 0:
                    k += 1
                    break
            k += 1
    rest = toks[k:]
    if "where" in rest:
        rest = rest[: rest.index("where")]
    if "{" in rest:
        rest = rest[: rest.index("{")]

    def first_path(seq: list[str]) -> list[str]:
        seq = [s for s in seq if s not in ("&", "mut", "dyn", "!", "unsafe", "'")]
        path = []
        for s in seq:
            if s == "::":
                continue
            if re.match(r"[A-Za-z_]", s):
                path.append(s)
                nxt = seq[seq.index(s) + 1] if seq.index(s) + 1 < len(seq) else ""
                if nxt != "::":
                    break
            else:
                break
        return path

    # top-level " for " splits trait and type
    depth, split = 0, None
    for idx, s in enumerate(rest):
        if s == "<":
            depth += 1
        elif s == ">":
            depth -= 1
        elif s == "for" and depth == 0:
            split = idx
            break
    idents = [s for s in rest if re.match(r"[A-Z][A-Za-z0-9_]*$", s)]
    if split is None:
        return first_path(rest), None, idents
    return first_path(rest[split + 1:]), first_path(rest[:split]), idents


def item_name(toks: list[Tok], k: int, kind: str) -> str:
    if kind == "impl":
        ty, _, _ = impl_names(toks[k:k + 200])
        return ty[-1] if ty else "impl"
    if kind == "use":
        return "use"
    j = k + 1
    while j < len(toks) and not re.match(r"[A-Za-z_]", toks[j].text):
        j += 1
    if kind == "macro_rules":
        j = k + 2
    return toks[j].text if j < len(toks) else "?"


VIS_RE = ("pub",)
KIND_WORDS = {"fn", "struct", "enum", "union", "trait", "type", "const", "static", "mod", "use", "impl", "macro_rules", "extern"}


def split_items(toks: list[Tok], start: int, end: int):
    """Yield (attrs, vis, kind, header_index, end_index) of items in a block."""
    i = start
    while i < end:
        attrs = []
        a0 = i
        while i < end and toks[i].text in ("#[", "#!["):
            j, text = parse_attr(toks, i)
            attrs.append(text)
            i = j
        if i >= end:
            break
        s = a0
        vis = ""
        if toks[i].text == "pub":
            vis = "pub"
            i += 1
            if i < end and toks[i].text == "(":
                j = i
                while j < end and toks[j].text != ")":
                    j += 1
                vis = "pub(" + " ".join(t.text for t in toks[i + 1:j]) + ")"
                i = j + 1
        k = i
        while k < end and toks[k].text in ("async", "unsafe", "const", "extern", "default") and not (
            toks[k].text == "const" and k + 1 < end and re.match(r"[A-Z_][A-Z0-9_]*$", toks[k + 1].text)
        ):
            if toks[k].text == "extern" and k + 1 < end and toks[k + 1].text == "crate":
                break
            if toks[k].text == "const" and k + 1 < end and toks[k + 1].text not in ("fn", "unsafe", "async", "extern"):
                break
            k += 1
        word = toks[k].text if k < end else ""
        if word == "macro_rules":
            kind = "macro_rules"
        elif word in KIND_WORDS:
            kind = word
        elif word == "":
            break
        else:
            # macro invocation or stray token at item level
            kind = "macro"
        e = item_end(toks, k, kind if kind != "macro" else "fn")
        if kind == "macro" and e <= k:
            e = k + 1
        yield attrs, vis, kind, k, min(e, end), s
        i = max(e, i + 1)


# ---------------------------------------------------------------- use trees


def parse_use(toks: list[str]) -> list[tuple[list[str], str | None]]:
    """Return (path, binding) pairs; binding None means glob."""
    out = []

    def tree(i: int, prefix: list[str]) -> int:
        path = list(prefix)
        while i < len(toks):
            t = toks[i]
            if t == "::":
                i += 1
            elif t == "{":
                i += 1
                while i < len(toks) and toks[i] != "}":
                    i = tree(i, path)
                    if i < len(toks) and toks[i] == ",":
                        i += 1
                return i + 1
            elif t == "*":
                out.append((path, None))
                return i + 1
            elif t in (",", "}", ";"):
                if path != prefix:
                    name = path[-1]
                    if name == "self":
                        path = path[:-1]
                        name = path[-1] if path else "self"
                    out.append((path, name))
                return i
            elif t == "as":
                alias = toks[i + 1]
                p = path[:-1] if path and path[-1] == "self" else path
                out.append((p, alias))
                return i + 2
            else:
                path.append(t)
                i += 1
        if path != prefix:
            out.append((path, path[-1]))
        return i

    i = 0
    if toks and toks[0] == "::":
        i = 1
    tree(i, [])
    return out


# ---------------------------------------------------------------- module tree


class Workspace:
    def __init__(self) -> None:
        self.modules: list[Module] = []
        self.roots: dict[str, Module] = {}
        self.files: dict[str, list[Module]] = defaultdict(list)
        self.raw: dict[str, str] = {}
        self.extern_names = set()

    def load(self, rel: str) -> list[Tok] | None:
        p = ROOT / rel
        if not p.exists():
            return None
        text = p.read_text(encoding="utf-8", errors="replace")
        self.raw[rel] = text
        return tokenize(strip_source(text))

    def declare(self, crate: str, rel: str, test: bool = False) -> None:
        """Register a root before any file is read, so that a crate sorted before
        a sibling still resolves its `use oxyde_sibling::…` imports to it."""
        self.roots[crate] = Module("", rel, None, crate, test, None, None)

    def build(self, crate: str, rel: str, test: bool = False) -> None:
        if crate not in self.roots:
            self.declare(crate, rel, test)
        root = self.roots[crate]
        self.parse_file(root, rel, mod_rs=True)

    def parse_file(self, module: Module, rel: str, mod_rs: bool) -> None:
        toks = self.load(rel)
        if toks is None:
            return
        self.files[rel].append(module)
        self.modules.append(module)
        base = PurePosixPath(rel).parent
        if not mod_rs:
            base = base / PurePosixPath(rel).stem
        start = self.inner_attributes(module, toks)
        self.parse_block(module, toks, start, len(toks), rel, base, PurePosixPath(rel).parent, None)

    def inner_attributes(self, module: Module, toks: list[Tok]) -> int:
        """Apply the leading #![cfg] of a file to its module; return the body start."""
        i = 0
        while i < len(toks) and toks[i].text == "#![":
            j, text = parse_attr(toks, i)
            c = cfg_of("#[" + text[3:], None)
            module.test = module.test or c.test
            module.target = module.target or c.target
            i = j
        return i

    def parse_block(self, module, toks, start, end, rel, base, attr_base, top):
        for attrs, vis, kind, k, e, s in split_items(toks, start, end):
            a = Attr()
            raw_path = None
            for text in attrs:
                m = re.match(r"#\[ path = (.*) \]", text)
                if m:
                    raw_path = True
                c = cfg_of(text, None)
                a.test = a.test or c.test
                a.target = a.target or c.target
            name = item_name(toks, k, kind)
            this_top = top or name
            test = module.test or a.test
            # A shared source can be mounted in both target-specific libraries.
            if module.target and a.target and module.target != a.target:
                continue
            target = module.target or a.target
            item = Item(kind, name, vis, toks[k].line, test, target, toks[k:e], this_top, module,
                        toks[k:min(e, k + 200)])
            module.items.setdefault(name, []).append(item)
            module.body.append(item)
            if kind == "use":
                words = [t.text for t in toks[k + 1:e - 1]]
                for path, binding in parse_use(words):
                    absolute = self.absolute(module, path)
                    if absolute is None:
                        continue
                    if binding is None:
                        module.globs.append((absolute, vis, item))
                    else:
                        module.variants.setdefault(binding, []).append((absolute, vis, item))
                        module.uses[binding] = (absolute, vis, item)
            elif kind == "mod":
                child_name = toks[k + 1].text
                child_target = target
                if toks[e - 1].text == ";":
                    path_attr = None
                    for text in attrs:
                        m = re.search(r"#\[ path = \s*\]", text)
                    # recover the path literal from the raw text of the attribute line(s)
                    raw = self.raw[rel].splitlines()
                    for ln in range(max(0, toks[s].line - 1), toks[k].line):
                        mm = re.search(r'#\[path\s*=\s*"([^"]+)"\]', raw[ln]) if ln < len(raw) else None
                        if mm:
                            path_attr = mm.group(1)
                    if path_attr:
                        child_rel = str(attr_base / path_attr)
                    else:
                        cand = base / f"{child_name}.rs"
                        child_rel = str(cand) if (ROOT / cand).exists() else str(base / child_name / "mod.rs")
                    child_rel = str(PurePosixPath(*_normalize(PurePosixPath(child_rel).parts)))
                    child = Module(child_name, child_rel, module, module.crate, test, child_target, None)
                    module.children[child_name] = child
                    is_mod_rs = child_rel.endswith("mod.rs") or bool(path_attr)
                    if path_attr:
                        # a #[path] file declares its children next to itself
                        self.parse_file_with_base(child, child_rel)
                    else:
                        self.parse_file(child, child_rel, mod_rs=is_mod_rs)
                else:
                    child = Module(child_name, rel, module, module.crate, test, child_target, this_top)
                    module.children[child_name] = child
                    self.modules.append(child)
                    body_start = next(j for j in range(k, e) if toks[j].text == "{") + 1
                    self.parse_block(child, toks, body_start, e - 1, rel, base / child_name, base / child_name, this_top)

    def parse_file_with_base(self, module: Module, rel: str) -> None:
        toks = self.load(rel)
        if toks is None:
            return
        self.files[rel].append(module)
        self.modules.append(module)
        p = PurePosixPath(rel)
        base = p.parent  # rustc: a #[path] file owns its directory
        start = self.inner_attributes(module, toks)
        self.parse_block(module, toks, start, len(toks), rel, base, p.parent, None)

    def absolute(self, module: Module, path: list[str]) -> list | None:
        """Absolute (root module, segments) of a path written in module."""
        if not path:
            return None
        head = path[0]
        if head == "crate":
            return [self.root_of(module), path[1:]]
        if head.startswith("oxyde_") and head in self.roots:
            return [self.roots[head], path[1:]]
        if head in ("self", "super"):
            m, i = module, 0
            while i < len(path) and path[i] in ("self", "super"):
                if path[i] == "super":
                    m = m.parent or m
                i += 1
            return [m, path[i:]]
        if head in module.children or head in module.items:
            return [module, path]
        self.extern_names.add(head)
        return ["extern", path]

    def root_of(self, module: Module) -> Module:
        while module.parent is not None:
            module = module.parent
        return module

    def resolve(self, start: Module, segs: list[str], depth: int = 0):
        """Return (module, item name or None) for absolute segments."""
        node, i = start, 0
        while i < len(segs):
            seg = segs[i]
            if seg in node.children:
                node = node.children[seg]
                i += 1
                continue
            if depth < 12 and seg in node.uses and seg not in node.items:
                target, _, _ = node.uses[seg]
                if target[0] == "extern":
                    return ("extern", target[1][0])
                return self.resolve(target[0], target[1] + segs[i + 1:], depth + 1)
            if seg in node.items:
                return (node, seg)
            # rustc takes a name from the glob whose module defines it, not from the first glob
            for prefix, _, _ in node.globs:
                if prefix[0] == "extern" or depth >= 12:
                    continue
                r = self.resolve(prefix[0], prefix[1] + segs[i:], depth + 1)
                if r and r[0] != "extern" and (r[1] is None or r[1] in r[0].items) and (r[1] is not None or r[0] is not prefix[0]):
                    return r
            return (node, seg)
        return (node, None)

    def resolve_all(self, start: Module, segs: list[str], where: str | None, depth: int = 0) -> list:
        """Like resolve, but follow every cfg variant of a use binding that a
        reference compiled for `where` (an OS or None for both) can reach."""
        node, i = start, 0
        while i < len(segs):
            seg = segs[i]
            if seg in node.children:
                node = node.children[seg]
                i += 1
                continue
            if depth < 12 and seg in node.uses and seg not in node.items:
                variants = node.variants.get(seg) or [node.uses[seg]]
                kept = [v for v in variants if v[2].target is None or where is None or v[2].target == where]
                out, keys = [], set()
                for target, _, _ in kept or variants:
                    if target[0] == "extern":
                        found = [("extern", target[1][0])]
                    else:
                        found = self.resolve_all(target[0], target[1] + segs[i + 1:], where, depth + 1)
                    for r in found:
                        key = (id(r[0]), r[1])
                        if key not in keys:
                            keys.add(key)
                            out.append(r)
                return out
            return [self.resolve(node, segs[i:], depth)]
        return [(node, None)]


def _normalize(parts):
    out = []
    for p in parts:
        if p == "..":
            out.pop()
        elif p != ".":
            out.append(p)
    return out


# ---------------------------------------------------------------- references


IDENT = re.compile(r"[A-Za-z_][A-Za-z0-9_]*$")
EXTERN_NAMES: set[str] = set()
DEFINING = {"fn", "let", "mut", "struct", "enum", "type", "trait", "const", "static", "mod", "as", "ref"}
RUST_WORDS = set("as break const continue crate else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while async await dyn Some None Ok Err Option Result Vec String Box".split())


def statement_cfg(toks: list[Tok]) -> tuple[set[int], dict[int, str]]:
    """Token indexes under a statement-level cfg inside an item: test-only
    indexes, and the OS of indexes gated to one target."""
    out: set[int] = set()
    targets: dict[int, str] = {}
    i = 1
    while i < len(toks):
        if toks[i].text == "#[":
            j, text = parse_attr(toks, i)
            c = cfg_of(text, None)
            if c.test or c.target:
                depth, k = 0, j
                while k < len(toks):
                    t = toks[k].text
                    if t in ("(", "[", "{"):
                        depth += 1
                    elif t in (")", "]", "}"):
                        depth -= 1
                        if depth < 0:
                            break
                        if depth == 0 and t == "}" and k + 1 < len(toks) and toks[k + 1].text not in ("else", ".", "?", ")"):
                            k += 1
                            break
                    elif t in (";", ",") and depth == 0:
                        k += 1
                        break
                    k += 1
                if c.test:
                    out.update(range(j, k))
                if c.target:
                    for x in range(j, k):
                        targets.setdefault(x, c.target)
            i = j
        else:
            i += 1
    return out, targets


def local_reference(toks: list[Tok], i: int, j: int) -> bool:
    """Whether the bare name toks[i] (path ending before j) can name a sibling item."""
    if i == 0 or toks[i - 1].text in DEFINING or toks[i - 1].text in (".", "'", "$"):
        return False
    # field and parameter names, named arguments and struct literal fields
    return not (j == i + 1 and j < len(toks) and toks[j].text == ":")


def references(ws: Workspace, item: Item):
    """Yield (line, module, item name) of internal targets used by an item."""
    module = item.module
    toks = item.toks
    seen = set()
    test_toks, stmt_targets = statement_cfg(toks)
    i = 0
    while i < len(toks):
        t = toks[i].text
        if IDENT.match(t) and not (i and (toks[i - 1].text == "::" or toks[i - 1].text == '"' and t in CFG_WORDS)):
            path = [t]
            j = i + 1
            while j + 1 < len(toks) and toks[j].text == "::" and IDENT.match(toks[j + 1].text):
                path.append(toks[j + 1].text)
                j += 2
            targets = []
            head = path[0]
            where = stmt_targets.get(i) or item.target
            if where and item.target and where != item.target:
                i = j
                continue
            if head in ("crate", "super", "self") or head in ws.roots:
                # visibility restrictions, receivers and bare roots name no item
                if len(path) > 1:
                    targets.append(ws.absolute(module, path))
            elif head in module.uses:
                # a binding declared under several cfg: every variant the item compiles with
                variants = module.variants.get(head) or [module.uses[head]]
                for absolute, _, use in variants:
                    if use.target is None or where is None or use.target == where:
                        targets.append([absolute[0], absolute[1] + path[1:]])
            elif head in module.children and len(path) > 1:
                targets.append([module, path])
            elif head in module.items and head != item.name and local_reference(toks, i, j):
                # a sibling item of the same module, named without a path
                targets.append([module, path])
            elif len(path) > 1 and head in EXTERN_NAMES and head not in module.items:
                targets.append(["extern", path])
            for target in targets:
                if target is None:
                    continue
                if target[0] == "extern":
                    yield (toks[i].line, "extern", target[1][0], i in test_toks, stmt_targets.get(i))
                    continue
                for r in ws.resolve_all(target[0], target[1], where):
                    if r and r[0] != "extern":
                        key = (r[0].file, r[1], toks[i].line)
                        if key not in seen:
                            seen.add(key)
                            yield (toks[i].line, r[0], r[1], i in test_toks, stmt_targets.get(i))
                    elif r:
                        yield (toks[i].line, "extern", r[1], i in test_toks, stmt_targets.get(i))
            i = j
        else:
            i += 1
    # names brought by glob imports: an identifier that is neither local nor
    # bound by a use resolves through the globs of its module chain.
    if item.kind == "use":
        return
    globs = []
    m = module
    while m is not None:
        globs += [(g, m) for g in m.globs if g[0][0] != "extern"]
        if m.top is None:
            break
        m = m.parent
    if not globs:
        return
    for i, tok in enumerate(toks):
        t = tok.text
        if not IDENT.match(t) or (i and toks[i - 1].text in ("::", ".", '"')):
            continue
        if t in module.items or t in module.uses or t in module.children or t in RUST_WORDS:
            continue
        if i and toks[i - 1].text in DEFINING:
            continue
        if i + 1 < len(toks) and toks[i + 1].text == ":":
            continue
        for (prefix, _, _), owner in globs:
            origin = ws.resolve(prefix[0], prefix[1])
            if not origin or origin[0] == "extern" or origin[1] is not None:
                continue
            node = origin[0]
            if t in node.items or t in node.uses or t in node.children:
                r = ws.resolve(node, [t])
                if r and r[0] != "extern":
                    key = (r[0].file, r[1], tok.line)
                    if key not in seen:
                        seen.add(key)
                        yield (tok.line, r[0], r[1], i in test_toks, stmt_targets.get(i))
                break


# ---------------------------------------------------------------- mapping


class Mapping:
    def __init__(self, config: dict) -> None:
        self.rules = config.get("rule", [])
        self.splits = {s["file"]: s for s in config.get("split", [])}
        self.crates = config["crates"]
        self.targets = config.get("target_split", [])
        self.changes = config.get("change", [])

    def by_target(self, file: str, crate: str | None, target: str | None) -> str | None:
        """Items gated to one OS in a shared file go to that OS crate."""
        if target is None or crate is None:
            return crate
        for rule in self.targets:
            if crate == rule["crate"] and fnmatch.fnmatchcase(file, rule["path"]) and not any(
                fnmatch.fnmatchcase(file, x) for x in rule.get("except", [])
            ):
                return rule.get(target, crate)
        return crate

    def change_for(self, src: str, dst: str, file: str, symbol: str, kind: str = "prod") -> dict | None:
        for change in self.changes:
            if change["id"][0] != ("C" if kind == "prod" else "T"):
                continue
            if change.get("from") not in (None, src) or change.get("to") not in (None, dst):
                continue
            if "files" in change and not any(fnmatch.fnmatchcase(file, f) for f in change["files"]):
                continue
            if "symbols" in change and not any(fnmatch.fnmatchcase(symbol, x) for x in change["symbols"]):
                continue
            return change
        return None

    def explicit(self, file: str) -> bool:
        return file in self.splits or any(r["path"] == file for r in self.rules)

    def crate_of(self, file: str, top: str | None) -> str | None:
        split = self.splits.get(file)
        if split is not None:
            if top is not None and top in split.get("items", {}):
                return split["items"][top]
            return split.get("default")
        result = None
        for rule in self.rules:
            if fnmatch.fnmatchcase(file, rule["path"]):
                result = rule["crate"]
        return result


def closure(crates: dict) -> dict:
    out = {}

    def visit(c, stack=()):
        if c in out:
            return out[c]
        if c in stack:
            raise SystemExit(f"cycle in matrix: {' -> '.join(stack + (c,))}")
        acc = set()
        for d in crates[c].get("deps", []):
            acc |= {d} | visit(d, stack + (c,))
        out[c] = acc
        return acc

    for c in crates:
        visit(c)
    return out


def lot_key(lot: str) -> tuple:
    m = re.match(r"(\d+)([a-z]?)", lot)
    return (int(m.group(1)), m.group(2))


# ---------------------------------------------------------------- analysis


def tracked_files() -> list[str]:
    if not GIT:
        return sorted(str(p.relative_to(ROOT)).replace("\\", "/") for p in ROOT.rglob("*.rs"))
    out = subprocess.check_output(["git", "ls-files", "*.rs"], cwd=ROOT, text=True)
    return [f for f in out.splitlines() if f.startswith(("src/", "tests/", "examples/", "crates/"))]


def is_test_path(f: str) -> bool:
    return "/tests/" in f or f.endswith("_tests.rs") or f.endswith("/tests.rs")


def is_example(f: str) -> bool:
    return f.startswith("examples/") or "/examples/" in f


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--report", type=Path)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--dump", type=Path, help="write every violating reference, one per line")
    parser.add_argument("--items", nargs="*", help="list top-level items of files with their users and targets")
    parser.add_argument("--self-test", action="store_true", help="check the analysis on a synthetic tree")
    parser.add_argument("--freeze", action="store_true", help="record the references the transformations cover")
    args = parser.parse_args(argv)
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8")
    if args.self_test:
        return self_test()

    config = tomllib.loads(CONFIG.read_text(encoding="utf-8"))
    EXTERN_NAMES.clear()
    mapping = Mapping(config)
    crates = mapping.crates
    reach = closure(crates)
    forbidden_third = {c: set(v.get("forbid", [])) for c, v in crates.items()}

    ws = Workspace()
    libs = [(lib.parents[1].name.replace("-", "_"), lib.relative_to(ROOT).as_posix())
            for lib in sorted((ROOT / "crates").glob("*/src/lib.rs"))]
    for crate, rel in libs:
        ws.declare(crate, rel)
    for crate, rel in libs:
        ws.build(crate, rel)
    ws.build("bin:oxyde", "src/main.rs")
    for f in sorted((ROOT / "src/bin").glob("*.rs")):
        ws.build("bin:" + f.stem, f"src/bin/{f.name}")
    for f in sorted((ROOT / "crates").glob("*/src/main.rs")):
        ws.build("bin:" + f.parents[1].name, f.relative_to(ROOT).as_posix())
    for f in sorted([*ROOT.glob("tests/*.rs"), *ROOT.glob("crates/*/tests/*.rs")]):
        ws.build("test:" + f.stem, f.relative_to(ROOT).as_posix(), test=True)
    for f in sorted([*ROOT.glob("examples/*.rs"), *ROOT.glob("crates/*/examples/*.rs")]):
        ws.build("example:" + f.stem, f.relative_to(ROOT).as_posix())

    # an impl block can leave its type: "impl Type" in a split names it
    for m in ws.modules:
        split = mapping.splits.get(m.file)
        if split is None or m.top is not None:
            continue
        for it in m.body:
            if it.kind == "impl" and f"impl {it.top}" in split.get("items", {}):
                it.top = f"impl {it.top}"

    files = tracked_files()
    unreached = [f for f in files if f not in ws.files]
    unassigned = sorted({m.file for m in ws.modules if mapping.crate_of(m.file, None) is None and not ws.files[m.file][0].test}
                        | {f for f in files if f in ws.files and not ws.files[f][0].test and mapping.crate_of(f, None) is None})
    split_unknown = []
    for file, split in mapping.splits.items():
        tops = {it.top for m in ws.files.get(file, []) for it in m.body if not it.test and it.kind not in ("use",)}
        missing = sorted(t for t in tops if t not in split.get("items", {}) and "default" not in split)
        if missing:
            split_unknown.append((file, missing))

    prod = defaultdict(list)   # (src, dst, target) -> [(file, line, symbol)]
    dev = defaultdict(list)
    later = defaultdict(list)
    visibility = defaultdict(list)
    reexports = defaultdict(list)
    third = defaultdict(lambda: defaultdict(set))
    third_violations = []
    impls = []
    extern_known = {n.replace("-", "_") for n in cargo_dependencies()} - ws.roots.keys()
    EXTERN_NAMES.update(extern_known)

    target_of = defaultdict(set)
    for m in ws.modules:
        for it in m.body:
            if m.top is None and it.kind != "use":
                target_of[(m.file, it.top)].add(it.target)

    def crate_for(module: Module, top: str | None, want: str | None = None) -> str | None:
        base, explicit = crate_base(module, top)
        if explicit:
            return base  # an item named in a split keeps its crate whatever its cfg
        m = module
        while m.top is not None and m.parent is not None and m.parent.file == m.file:
            m = m.parent
        target = m.target if m.target and (m.parent is None or m.parent.target != m.target) else None
        variants = target_of.get((module.file, top), set())
        if want in variants:
            target = want or target
        elif len(variants) == 1:
            target = next(iter(variants)) or target
        return mapping.by_target(module.file, base, target)

    def crates_for(module: Module, top: str | None, want: str | None) -> list:
        """Crates a reference compiled for `want` reaches: one per OS when the
        name is defined once per target and the reference compiles on both."""
        variants = target_of.get((module.file, top), set())
        if want not in variants and len(variants) > 1 and None not in variants and not crate_base(module, top)[1]:
            return sorted({crate_for(module, top, v) for v in variants}, key=str)
        return [crate_for(module, top, want)]

    def crate_base(module: Module, top: str | None) -> str | None:
        # a separate test file follows the module that declares it
        m = module
        while is_test_path(m.file) and m.parent is not None and not mapping.explicit(m.file):
            top = m.name if m.parent.top is None else m.parent.top
            m = m.parent
            while m.top is not None and m.parent is not None and m.parent.file == m.file:
                m = m.parent
        return mapping.crate_of(m.file, top), top in mapping.splits.get(m.file, {}).get("items", {})

    def item_vis(module: Module, name: str | None) -> str:
        if name is None:
            return "module"
        its = module.items.get(name)
        if not its:
            return "?"
        vis = [it.vis for it in its if it.kind not in ("use", "impl")]
        return vis[0] if vis else "?"

    def module_vis_chain(module: Module) -> str:
        """Most restrictive visibility of the module declarations on the path."""
        m, worst = module, "pub"
        while m.parent is not None:
            decl = [it for it in m.parent.items.get(m.name, []) if it.kind == "mod"]
            if decl and decl[0].vis != "pub":
                worst = decl[0].vis or "private"
            m = m.parent
        return worst

    inbound = defaultdict(set)
    outbound = defaultdict(set)
    planned = defaultdict(list)
    used_edges = set()
    for module in ws.modules:
        for item in module.body:
            src = crate_for(module, item.top, item.target)
            if src is None:
                continue
            kind = "dev" if item.test or is_test_path(module.file) or is_example(module.file) else "prod"
            if item.kind == "mod":
                continue  # inline bodies are read through their own items
            if item.kind == "use":
                if item.vis.startswith("pub"):
                    words = [t.text for t in item.toks[1:-1]]
                    for path, binding in parse_use(words):
                        absolute = ws.absolute(module, path)
                        if not absolute or absolute[0] == "extern":
                            continue
                        r = ws.resolve(absolute[0], absolute[1])
                        if r and r[0] != "extern":
                            dst = crate_for(r[0], r[0].top if r[1] is None else top_of(r[0], r[1]))
                            if dst and dst != src:
                                reexports[(src, dst)].append((module.file, item.line, ".".join(path)))
                continue
            item_kind = kind
            for line, target, name, stmt_test, stmt_target in references(ws, item):
                kind = "dev" if stmt_test else item_kind
                if target == "extern":
                    if name in extern_known:
                        third[src][kind].add(name)
                        if kind == "prod" and name in forbidden_third.get(src, ()):
                            change = mapping.change_for(src, "extern", module.file, "extern " + name)
                            if change is not None:
                                planned[change["id"]].append((module.file, line, f"{src} → {name}", "prod", src))
                            else:
                                third_violations.append((src, name, module.file, line))
                    continue
                dtop = top_of(target, name) if name else target.top
                symbol = "::".join(target.path() + ([name] if name else []))
                for dst in crates_for(target, dtop, stmt_target or item.target or module.target):
                    if args.items is not None:
                        inbound[(target.file, dtop)].add((src, kind))
                        outbound[(module.file, item.top)].add((dst, kind, symbol))
                    if dst is None or dst == src:
                        continue
                    entry = (module.file, line, symbol)
                    tgt = item.target or module.target or "any"
                    bad = None
                    if kind == "prod":
                        used_edges.add((src, dst))
                        if dst not in crates[src].get("deps", []):
                            bad = prod, (src, dst, tgt)
                        elif lot_key(crates[dst]["lot"]) > lot_key(crates[src]["lot"]):
                            bad = later, (src, dst)
                    elif src in reach.get(dst, set()) or (dst not in crates[src].get("deps", []) and dst not in crates[src].get("dev", [])):
                        bad = dev, (src, dst, tgt)
                    elif lot_key(crates[dst]["lot"]) > lot_key(crates[src]["lot"]) and src != "integration-tests":
                        bad = dev, (src, dst, "lot " + crates[dst]["lot"])
                    if bad is not None:
                        change = mapping.change_for(src, dst, module.file, symbol, kind)
                        if change is not None:
                            planned[change["id"]].append((module.file, line, f"{src} → {dst} : {symbol}", kind, src))
                        else:
                            bad[0][bad[1]].append(entry)
                    if kind == "prod":
                        vis = item_vis(target, name)
                        chain = module_vis_chain(target)
                        if vis not in ("pub", "module", "?") or chain != "pub":
                            visibility[(src, dst)].append((module.file, line, symbol, vis if vis not in ("pub",) else "mod " + chain))
            if item.kind == "impl" and not item.test:
                ty, trait, idents = impl_names(item.header)
                impls.append((module, item, src, ty, trait, idents))

    impl_violations = []
    for module, item, src, ty, trait, idents in impls:
        def crate_path(path):
            if not path:
                return None
            target = ws.absolute(module, path) if path[0] in ("crate", "super", "self") or path[0] in ws.roots else None
            if target is None:
                m = module
                if path[0] in m.uses:
                    a, _, _ = m.uses[path[0]]
                    if a[0] == "extern":
                        return "extern"
                    target = [a[0], a[1] + path[1:]]
                elif path[0] in m.items:
                    return crate_for(m, path[0], item.target)
                else:
                    return "extern"
            if target[0] == "extern":
                return "extern"
            r = ws.resolve(target[0], target[1])
            if not r or r[0] == "extern":
                return "extern"
            return crate_for(r[0], top_of(r[0], r[1]) if r[1] else r[0].top, item.target)
        tc = crate_path(ty)
        found = None
        if trait is None:
            if tc not in (src, "extern", None):
                found = (module.file, item.line, "inherent", "::".join(ty), src, tc)
        else:
            rc = crate_path(trait)
            local = {tc, rc} | {crate_path([x]) for x in idents}
            if src not in local:
                found = (module.file, item.line, "::".join(trait) + " for " + "::".join(ty), "::".join(ty), src, f"{rc}/{tc}")
        if found:
            change = mapping.change_for(src, tc if tc not in ("extern", None) else None, module.file, "impl " + found[3])
            if change is not None:
                planned[change["id"]].append((module.file, item.line, f"impl {found[2]} {found[3]} ({src})", "prod", src))
            else:
                impl_violations.append(found)

    paths = []
    for rel, text in ws.raw.items():
        if rel.startswith("tests/") or is_example(rel) or is_test_path(rel):
            continue
        for n, line in enumerate(text.splitlines(), 1):
            if re.search(r'CARGO_MANIFEST_DIR|CARGO_BIN_EXE', line):
                paths.append((rel, n, line.strip()))
                continue
            for m in re.finditer(r'(?:include_(?:str|bytes)!\(\s*|#\[path\s*=\s*)"([^"]+)"', line):
                target = PurePosixPath(*_normalize((PurePosixPath(rel).parent / m.group(1)).parts))
                declared = [x for x in ws.modules if x.parent is not None and x.parent.file == rel
                            and x.file.endswith(m.group(1).lstrip("./")) and x.file != rel]
                if declared and all(is_test_path(x.file) or x.test for x in declared):
                    continue  # test module declared by this file
                inside = str(target).startswith("src/")
                if inside and (is_test_path(str(target)) or str(target) in ws.files and all(
                        m.parent is not None and m.parent.file == rel for m in ws.files[str(target)])):
                    continue  # a module file of the including file moves with it
                if not inside or mapping.crate_of(str(target), None) != mapping.crate_of(rel, None):
                    paths.append((rel, n, line.strip()))

    if args.items is not None:
        for f in args.items:
            print(f"== {f}")
            tops = []
            for m in ws.files.get(f, []):
                for it in m.body:
                    if m.top is None and it.top not in [t for t, _ in tops] and it.kind != "use":
                        tops.append((it.top, it))
            for top, it in tops:
                users = sorted({c for c, k in inbound[(f, top)] if k == "prod"})
                tusers = sorted({c for c, k in inbound[(f, top)] if k == "dev"} - set(users))
                outs = sorted({f"{c}:{sym.split('::')[-1]}" for c, k, sym in outbound[(f, top)] if k == "prod" and c != crate_for(it.module, top)})
                flag = "T" if it.test else " "
                print(f"  {flag} {it.kind:6} {top:34} L{it.line:<5} users={','.join(users) or '-'}{' tests=' + ','.join(tusers) if tusers else ''}  needs={' '.join(outs[:10]) or '-'}")
        return 0
    stale = [c["id"] for c in mapping.changes if not planned.get(c["id"]) and not c.get("structural")]
    unused_edges = [(c, d) for c, spec in crates.items() for d in spec.get("deps", [])
                    if (c, d) not in used_edges and d not in spec.get("pending", {})]
    allowed_unreached = config.get("unreached", {}).get("allow", [])
    stray = [f for f in unreached if not any(fnmatch.fnmatchcase(f, x) for x in allowed_unreached)]
    # a transformation must be done before its source crate is extracted
    changes = {c["id"]: c for c in mapping.changes}
    order = sorted({(cid, src, crates[src]["lot"]) for cid, entries in planned.items() for *_, src in entries
                    if src in crates and lot_key(changes[cid]["lot"]) > lot_key(crates[src]["lot"])})
    # covered references are frozen: a new one, or one that disappeared, needs --freeze
    current = sorted(f"{cid}\t{kind}\t{f}\t{d}" for cid, entries in planned.items() for f, _, d, kind, _ in entries)
    baseline_file = CONFIG.with_name("planned-references.tsv")
    if args.freeze:
        baseline_file.write_text("".join(x + "\n" for x in current), encoding="utf-8", newline="\n")
    baseline = baseline_file.read_text(encoding="utf-8").splitlines() if baseline_file.exists() else []
    added = sorted((Counter(current) - Counter(baseline)).elements())
    removed = sorted((Counter(baseline) - Counter(current)).elements())
    checks = {"stale": stale, "unused": unused_edges, "stray": stray, "order": order, "added": added, "removed": removed}

    if args.dump:
        lines = []
        for label, table in (("prod", prod), ("later", later), ("dev", dev)):
            for key, entries in sorted(table.items()):
                for f, l, sym in sorted(set(entries)):
                    lines.append(f"{label}\t{' -> '.join(key[:2])}\t{key[2] if len(key) > 2 else ''}\t{f}:{l}\t{sym}")
        lines += [f"unassigned\t\t\t{f}\t" for f in unassigned]
        lines += [f"split\t\t\t{f}\t{','.join(m)}" for f, m in split_unknown]
        lines += [f"third\t{c} -> {lib}\t\t{f}:{l}\t{lib}" for c, lib, f, l in third_violations]
        lines += [f"impl\t{r[4]} -> {r[5]}\t\t{r[0]}:{r[1]}\t{r[2]}" for r in impl_violations]
        lines += [f"unused\t{c} -> {d}\t\t\t" for c, d in unused_edges]
        lines += [f"stray\t\t\t{f}\t" for f in stray]
        lines += [f"stale\t\t\t\t{c}" for c in stale]
        lines += [f"order\t{src}\tlot {lot}\t\t{cid}" for cid, src, lot in order]
        lines += [f"added\t\t\t\t{x}" for x in added] + [f"removed\t\t\t\t{x}" for x in removed]
        args.dump.write_text("\n".join(lines) + "\n", encoding="utf-8")
    report = render(crates, ws, files, unreached, unassigned, split_unknown, prod, dev, later, visibility,
                    reexports, third, third_violations, impl_violations, paths, mapping, planned, used_edges, checks)
    if args.report:
        args.report.write_text(report, encoding="utf-8", newline="\n")
    else:
        sys.stdout.write(report)
    failures = (len(unused_edges) + len(unassigned) + len(split_unknown) + len(prod) + len(later) + len(third_violations)
                + len(impl_violations) + len(stale) + len(dev) + len(stray) + len(order) + len(added) + len(removed))
    print(f"violations: unused-edges={len(unused_edges)} unassigned={len(unassigned)} split={len(split_unknown)} prod={len(prod)} "
          f"later={len(later)} gpui={len(third_violations)} impl={len(impl_violations)} dev={len(dev)} "
          f"unreached={len(stray)} order={len(order)} frozen=+{len(added)}/-{len(removed)} "
          f"visibility={sum(len(v) for v in visibility.values())} planned={sum(len(v) for v in planned.values())} stale={len(stale)}", file=sys.stderr)
    for x in added[:20]:
        print("not frozen:", x.replace("\t", " | "), file=sys.stderr)
    for x in removed[:20]:
        print("gone:", x.replace("\t", " | "), file=sys.stderr)
    return 1 if args.check and failures else 0


def top_of(module: Module, name: str | None) -> str | None:
    if module.top is not None:
        return module.top
    if name is None:
        return None
    its = module.items.get(name)
    return its[0].top if its else name


def cargo_dependencies() -> set[str]:
    data = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    names = set()

    def collect(table):
        for key in ("dependencies", "dev-dependencies", "build-dependencies"):
            for name, spec in table.get(key, {}).items():
                names.add(spec.get("package", name) if isinstance(spec, dict) else name)
                names.add(name)
    # Every member declares its own third-party dependencies.
    manifests = [data]
    for member in data.get("workspace", {}).get("members", []):
        manifests.append(tomllib.loads((ROOT / member / "Cargo.toml").read_text(encoding="utf-8")))
    for manifest in manifests:
        collect(manifest)
        for target in manifest.get("target", {}).values():
            collect(target)
    if "kamadak-exif" in names:
        names.add("exif")
    return names | {"gpui", "std", "core", "alloc"} - {"std", "core", "alloc"}


def fmt_entries(entries, limit=6):
    shown = ", ".join(f"`{f}:{l}` {s}" for f, l, s, *rest in entries[:limit])
    more = len(entries) - limit
    return shown + (f" (+{more})" if more > 0 else "")


def render(crates, ws, files, unreached, unassigned, split_unknown, prod, dev, later, visibility, reexports,
           third, third_violations, impl_violations, paths, mapping, planned, used_edges, checks) -> str:
    if GIT:
        sha = subprocess.check_output(["git", "rev-parse", "--short", "HEAD"], cwd=ROOT, text=True).strip()
        dirty = subprocess.check_output(["git", "status", "--porcelain", "--", "src", "tests", "examples"], cwd=ROOT, text=True).strip()
    else:
        sha, dirty = "self-test", ""
    out = []
    w = out.append
    w("# Graphe des crates cibles — rapport généré")
    w("")
    w(f"Généré par `scripts/migration/crate_graph.py` sur {sha}{' (sources modifiées)' if dirty else ''} avec `scripts/migration/crate-map.toml`. Ne pas modifier à la main.")
    w("")
    w("| Contrôle | Résultat |")
    w("|---|---:|")
    w(f"| Fichiers Rust suivis sous src, tests, examples et crates | {len(files)} |")
    w(f"| Fichiers hors de l'arbre des modules / non autorisés | {len(unreached)} / {len(checks['stray'])} |")
    w(f"| Fichiers de production sans crate cible | {len(unassigned)} |")
    w(f"| Fichiers découpés avec éléments non affectés | {len(split_unknown)} |")
    w(f"| Arêtes de production hors matrice | {len(prod)} |")
    w(f"| Arêtes autorisées vers une crate extraite plus tard | {len(later)} |")
    w(f"| Impl contraires à la règle orpheline ou inhérentes hors crate | {len(impl_violations)} |")
    w(f"| Usages interdits de GPUI | {len(third_violations)} |")
    w(f"| Arêtes de tests à déplacer ou à autoriser | {len(dev)} |")
    w(f"| Références de production vers un élément non public d'une autre crate | {sum(len(v) for v in visibility.values())} |")
    w(f"| Transformations planifiées / références couvertes | {len(mapping.changes)} / {sum(len(v) for v in planned.values())} |")
    stale = checks["stale"]
    w(f"| Transformations sans référence correspondante | {len(stale)}{' : ' + ', '.join(stale) if stale else ''} |")
    order = checks["order"]
    w(f"| Transformations prévues après l'extraction de leur crate source | {len(order)}{' : ' + ', '.join(sorted({o[0] for o in order})) if order else ''} |")
    w(f"| Références couvertes absentes de l'inventaire figé / disparues | {len(checks['added'])} / {len(checks['removed'])} |")
    w("")
    w("## Transformations planifiées")
    w("")
    w("Chaque référence qui franchit une frontière interdite doit relever d'une transformation ci-dessous. Une référence sans transformation apparaît dans les sections de violations.")
    w("")
    w("| Id | Lot | Transformation | Références (prod/tests) | Exemples |")
    w("|---|---|---|---:|---|")
    for c in mapping.changes:
        entries = planned.get(c["id"], [])
        p = sum(1 for e in entries if e[3] == "prod")
        examples = ", ".join(f"`{f}:{l}` {d}" for f, l, d, *_ in sorted(entries)[:4])
        more = f" (+{len(entries) - 4})" if len(entries) > 4 else ""
        w(f"| {c['id']} | {c['lot']} | {c['action']} | {p}/{len(entries) - p} | {examples}{more} |")
    w("")

    def section(title, rows, header, fmt):
        w(f"## {title}")
        w("")
        if not rows:
            w("Aucun.")
            w("")
            return
        w(header)
        w("|" + "---|" * header.count("|", 1))
        for row in rows:
            w(fmt(row))
        w("")

    if unreached:
        section("Fichiers hors de l'arbre des modules", unreached, "| Fichier |", lambda f: f"| `{f}` |")
    section("Fichiers de production sans crate cible", unassigned, "| Fichier |", lambda f: f"| `{f}` |")
    section("Fichiers découpés incomplets", split_unknown, "| Fichier | Éléments sans destination |",
            lambda r: f"| `{r[0]}` | {', '.join(r[1])} |")
    section("Arêtes de production hors matrice", sorted(prod.items()), "| Source → destination | Cible | Références |",
            lambda r: f"| {r[0][0]} → {r[0][1]} | {r[0][2]} | {len(r[1])} : {fmt_entries(r[1])} |")
    section("Arêtes vers une crate extraite plus tard", sorted(later.items()), "| Source → destination | Références |",
            lambda r: f"| {r[0][0]} → {r[0][1]} | {len(r[1])} : {fmt_entries(r[1])} |")
    section("Impl à déplacer (règle orpheline, impl inhérentes)", impl_violations,
            "| Emplacement | Impl | Crate de l'impl | Crates du trait/type |",
            lambda r: f"| `{r[0]}:{r[1]}` | {r[2]} | {r[4]} | {r[5]} |")
    section("Usages interdits de bibliothèques tierces", third_violations, "| Crate | Bibliothèque | Emplacement |",
            lambda r: f"| {r[0]} | {r[1]} | `{r[2]}:{r[3]}` |")
    section("Tests dépendant d'une crate consommatrice ou non déclarée", sorted(dev.items()),
            "| Source → destination | Cible | Références |",
            lambda r: f"| {r[0][0]} → {r[0][1]} | {r[0][2]} | {len(r[1])} : {fmt_entries(r[1])} |")

    w("## Dépendances internes de production")
    w("")
    w("Arêtes de la matrice effectivement utilisées par le code actuel, hors transformations planifiées. Une arête autorisée mais inutilisée est à retirer de la matrice ou à justifier.")
    w("")
    w("| Crate | Utilisées | Introduites par une transformation | Autorisées sans usage |")
    w("|---|---|---|---|")
    for c, spec in crates.items():
        used = sorted(d for d in spec.get("deps", []) if (c, d) in used_edges)
        pending = spec.get("pending", {})
        unused = sorted(d for d in spec.get("deps", []) if (c, d) not in used_edges and d not in pending)
        later_edges = sorted(f"{d} ({pending[d]})" for d in pending)
        w(f"| {c} | {', '.join(used) or '—'} | {', '.join(later_edges) or '—'} | {', '.join(unused) or '—'} |")
    w("")

    w("## Visibilités à élargir")
    w("")
    w("Références de production entre crates distinctes vers un élément ou un module non `pub`. Chaque ligne exige d'élargir la visibilité, de déplacer l'élément ou de passer par une API existante.")
    w("")
    if visibility:
        w("| Source → destination | Éléments distincts | Exemples |")
        w("|---|---:|---|")
        for (s, d), entries in sorted(visibility.items()):
            distinct = sorted({e[2] for e in entries})
            w(f"| {s} → {d} | {len(distinct)} | {', '.join('`' + x + '`' for x in distinct[:8])}{' …' if len(distinct) > 8 else ''} |")
    else:
        w("Aucune.")
    w("")

    w("## Réexportations entre crates")
    w("")
    if reexports:
        w("| Crate qui réexporte → crate d'origine | Réexportations |")
        w("|---|---|")
        for (s, d), entries in sorted(reexports.items()):
            w(f"| {s} → {d} | {len(entries)} : {fmt_entries(entries)} |")
    else:
        w("Aucune.")
    w("")

    w("## Bibliothèques tierces par crate cible")
    w("")
    w("| Crate | Production | Tests seulement |")
    w("|---|---|---|")
    for c in crates:
        p = sorted(third[c]["prod"])
        d = sorted(third[c]["dev"] - third[c]["prod"])
        w(f"| {c} | {', '.join(p) or '—'} | {', '.join(d) or '—'} |")
    w("")

    w("## Chemins relatifs au package dans le code de production")
    w("")
    w("Inclusions et `#[path]` qui sortent de `src/` ou visent un fichier d'une autre crate, et variables de Cargo propres au package. Chacune change avec le manifest de sa crate.")
    w("")
    w("| Emplacement | Crate cible | Code |")
    w("|---|---|---|")
    for rel, n, line in paths:
        crate = mapping.crate_of(rel, None) or "?"
        w(f"| `{rel}:{n}` | {crate} | `{line.replace('|', '\\|')[:110]}` |")
    w("")

    w("## Affectation des fichiers de production")
    w("")
    counts = defaultdict(lambda: [0, 0])
    for f in files:
        if f in ws.files and not ws.files[f][0].test and not is_test_path(f):
            c = mapping.crate_of(f, None) or "?"
            if f in mapping.splits:
                c = "découpé"
            counts[c][0] += 1
            counts[c][1] += ws.raw.get(f, "").count("\n")
    w("| Crate | Fichiers | Lignes |")
    w("|---|---:|---:|")
    for c in list(crates) + ["découpé", "?"]:
        if c in counts:
            w(f"| {c} | {counts[c][0]} | {counts[c][1]} |")
    w("")
    w("Fichiers découpés : " + ", ".join(f"`{f}`" for f in sorted(mapping.splits)) + ".")
    w("")
    return "\n".join(out) + "\n"


SELF_TEST_FILES = {
    "crates/oxyde-aa/src/lib.rs": "use oxyde_zz::Thing;\npub fn sibling() -> Thing { Thing }\n",
    "crates/oxyde-ww/src/main.rs": "mod entry;\nfn main() { entry::run(); }\n",
    "crates/oxyde-ww/src/entry.rs": "pub fn run() {\n    gpui::div();\n    oxyde_zz::Thing;\n}\n",
    "crates/oxyde-zz/src/lib.rs": "mod first;\nmod second;\npub use first::*;\npub use second::*;\n",
    "crates/oxyde-zz/src/first.rs": "pub struct Other;\n",
    "crates/oxyde-zz/src/second.rs": "pub struct Thing;\n",
    "crates/oxyde-mm/src/lib.rs": "pub mod a;\npub mod b;\npub mod e;\npub mod g;\npub mod s;\npub mod fl;\npub mod nu;\npub mod dual;\n"
                  "#[path = \"../extra/u.rs\"]\npub mod u;\n"
                  "#[cfg(target_os = \"windows\")]\nmod w;\n#[cfg(target_os = \"linux\")]\nmod l;\n"
                  "#[cfg(not(target_os = \"windows\"))]\nuse l::Impl as Current;\n"
                  "#[cfg(target_os = \"windows\")]\nuse w::Impl as Current;\n"
                  "pub fn current() -> Current { Current }\n"
                  "pub fn stmt() {\n    #[cfg(target_os = \"windows\")]\n    {\n        let _x: Current = Current;\n    }\n}\n"
                  "pub fn both() { crate::dual::run(); }\n"
                  "pub fn only_linux() {\n    #[cfg(target_os = \"linux\")]\n    crate::dual::run();\n}\n",
    "crates/oxyde-mm/src/a.rs": "use crate::b::Thing;\npub trait Marker {}\npub fn f() -> Thing { crate::b::make() }\n"
                "pub(crate) fn hidden() {}\n"
                "impl std::fmt::Display for crate::b::Thing {\n"
                "    fn fmt(&self, _: &mut std::fmt::Formatter) -> std::fmt::Result { Ok(()) }\n}\n"
                "#[cfg(test)]\n#[path = \"a/tests/t.rs\"]\nmod tests;\n",
    "crates/oxyde-mm/src/a/tests/t.rs": "#[test]\nfn t() { crate::b::make(); }\n",
    "crates/oxyde-mm/src/b.rs": "pub struct Thing;\npub fn make() -> Thing {\n    #[cfg(test)]\n    crate::a::hidden();\n    Thing\n}\n"
                "pub use self::inner::*;\nmod inner { pub fn deep() {} }\nimpl crate::a::Marker for Thing {}\n"
                "pub struct Wire {\n    #[serde(with = \"crate::a::hidden\")]\n    pub field: u8,\n}\n",
    "crates/oxyde-mm/src/e.rs": "pub fn early() { crate::a::f(); }\nimpl crate::b::Thing {\n    pub fn extra(&self) {}\n}\n",
    "crates/oxyde-mm/src/g.rs": "pub fn uses_gpui() {\n    gpui::div();\n    crate::a::f();\n    exif::read();\n}\npub fn via() { let _ = crate::Current; }\n",
    "crates/oxyde-mm/src/s.rs": "pub struct Shared;\npub fn low_fn() -> Shared { Shared }\npub fn forgotten() {}\n"
                "#[cfg(target_os = \"windows\")]\npub fn kept() { crate::w::only(); }\n"
                "pub struct LowWire {\n    #[serde(default = \"shared_default\")]\n    pub v: u8,\n}\n"
                "pub fn shared_default() -> u8 { 0 }\n",
    "crates/oxyde-mm/src/fl.rs": "#![cfg(target_os = \"linux\")]\npub fn on_linux() { crate::a::f(); }\n"
                 "#[cfg(windows)] pub fn impossible() { crate::a::f(); }\n"
                 "pub fn block() { #[cfg(windows)] crate::a::f(); }\n",
    "crates/oxyde-mm/src/nu.rs": "#[cfg(unix)]\npub fn un() { crate::a::f(); }\n#[cfg(not(unix))]\npub fn nu() { crate::a::f(); }\n"
                 "#[cfg(target_family = \"unix\")]\npub fn fam() { crate::a::f(); }\n",
    "crates/oxyde-mm/src/dual.rs": "#[cfg(target_os = \"windows\")]\npub fn run() {}\n#[cfg(target_os = \"linux\")]\npub fn run() { crate::a::f(); }\n",
    "crates/oxyde-mm/src/w.rs": "pub struct Impl;\npub fn only() { crate::b::deep(); crate::a::hidden(); }\n",
    "crates/oxyde-mm/src/l.rs": "pub struct Impl;\n",
    "crates/oxyde-mm/src/stray.rs": "pub fn nobody() {}\n",
    "crates/oxyde-mm/src/allowed.rs": "pub fn compiled_apart() {}\n",
    "crates/oxyde-mm/extra/u.rs": "pub fn unmapped() {}\n",
}

SELF_TEST_CONFIG = """
[crates.early]
lot = "0"
deps = ["high"]
[crates.low]
lot = "1"
deps = []
forbid = ["gpui", "exif"]
[crates.high]
lot = "2"
deps = ["low"]
[crates.native]
lot = "3"
deps = ["low", "high", "early"]
[crates.nativel]
lot = "3"
deps = []
[unreached]
allow = ["crates/oxyde-mm/src/allowed.rs"]
[[rule]]
path = "crates/oxyde-mm/src/*"
crate = "high"
[[rule]]
path = "crates/oxyde-aa/*"
crate = "low"
[[rule]]
path = "crates/oxyde-ww/*"
crate = "low"
[[rule]]
path = "crates/oxyde-zz/*"
crate = "high"
[[rule]]
path = "crates/oxyde-mm/src/b.rs"
crate = "low"
[[rule]]
path = "crates/oxyde-mm/src/g.rs"
crate = "low"
[[rule]]
path = "crates/oxyde-mm/src/e.rs"
crate = "early"
[[split]]
file = "crates/oxyde-mm/src/s.rs"
items = { Shared = "high", low_fn = "low", kept = "high", LowWire = "low", shared_default = "high" }
[[target_split]]
path = "crates/oxyde-mm/src/*"
crate = "high"
windows = "native"
linux = "nativel"
[[change]]
id = "C1"
lot = "1"
from = "low"
symbols = ["a::Marker"]
action = "planned"
[[change]]
id = "C2"
lot = "1"
symbols = ["nothing"]
action = "stale"
[[change]]
id = "C3"
lot = "3"
from = "low"
symbols = ["s::Shared"]
action = "planned after the extraction of low"
"""

CLEAN_FILES = {
    "crates/oxyde-mm/src/lib.rs": "pub mod a;\npub mod b;\n",
    "crates/oxyde-mm/src/a.rs": "pub fn f() { crate::b::g(); }\n",
    "crates/oxyde-mm/src/b.rs": "pub fn g() {}\n",
}

CLEAN_CONFIG = """
[crates.top]
lot = "2"
deps = ["base"]
[crates.base]
lot = "1"
deps = []
[[rule]]
path = "crates/oxyde-mm/src/*"
crate = "top"
[[rule]]
path = "crates/oxyde-mm/src/b.rs"
crate = "base"
"""


def run_tree(base: Path, files: dict, config: str, *extra: str) -> tuple[int, list[list[str]], str]:
    """Run the analysis on a synthetic tree; return exit code, dump rows and report."""
    import io
    global ROOT, CONFIG, GIT
    for rel, text in files.items():
        (base / rel).parent.mkdir(parents=True, exist_ok=True)
        (base / rel).write_text(text, encoding="utf-8")
    (base / "Cargo.toml").write_text("[package]\nname = 'x'\n[workspace]\nmembers = ['reader']\n", encoding="utf-8")
    (base / "reader").mkdir(exist_ok=True)
    (base / "reader/Cargo.toml").write_text("[dependencies]\nkamadak-exif = '0.6'\n", encoding="utf-8")
    (base / "map.toml").write_text(config, encoding="utf-8")
    saved = ROOT, CONFIG, GIT
    ROOT, CONFIG, GIT = base, base / "map.toml", False
    dump, report_file = base / "dump.tsv", base / "r.md"
    old_err, sys.stderr = sys.stderr, io.StringIO()
    try:
        code = main(["--dump", str(dump), "--report", str(report_file), "--check", *extra])
    finally:
        sys.stderr = old_err
        ROOT, CONFIG, GIT = saved
    rows = [line.split("\t") for line in dump.read_text(encoding="utf-8").splitlines() if line]
    return code, rows, report_file.read_text(encoding="utf-8")


def self_test() -> int:
    """Check every failure of --check on a synthetic tree, then a clean tree."""
    import tempfile
    failures = []
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp) / "faulty"
        code, rows, report = run_tree(base, SELF_TEST_FILES, SELF_TEST_CONFIG)

        def has(label, edge=None, sym=None, at=None):
            return any(r[0] == label and (edge is None or r[1] == edge) and (sym is None or r[4] == sym)
                       and (at is None or r[3] == at) for r in rows)

        def at(file, text):
            return f"{file}:{SELF_TEST_FILES[file].splitlines().index(text) + 1}"

        lib_stmt = at("crates/oxyde-mm/src/lib.rs", "        let _x: Current = Current;")
        both, linux_only = at("crates/oxyde-mm/src/lib.rs", "pub fn both() { crate::dual::run(); }"), at("crates/oxyde-mm/src/lib.rs", "    crate::dual::run();")
        via = at("crates/oxyde-mm/src/g.rs", "pub fn via() { let _ = crate::Current; }")
        expectations = [
            (has("dev", "low -> high", "a::hidden"), "statement-level cfg(test) reference reported as a test cycle"),
            (has("later", "early -> high", "a::f"), "allowed edge towards a crate extracted later"),
            (not has("prod", sym="a::Marker"), "the planned change C1 covers low -> high a::Marker"),
            (has("prod", "low -> high", "a::f", "crates/oxyde-mm/src/g.rs:3"), "production edge outside the matrix"),
            (has("prod", "low -> high", "a::hidden", "crates/oxyde-mm/src/b.rs:11"), "path given to a serde attribute"),
            (has("prod", "high -> native", "w::Impl") and has("prod", "high -> nativel", "l::Impl"),
             "use bindings under distinct cfg, cfg(target_os = \"linux\")"),
            (has("prod", "high -> native", "w::Impl", lib_stmt) and not has("prod", "high -> nativel", at=lib_stmt),
             "statement-level cfg(target_os) selects the use variant"),
            (has("prod", "nativel -> high", "a::f", "crates/oxyde-mm/src/fl.rs:2"), "file-level #![cfg(target_os)]"),
            (not any(has("prod", edge, "a::f", f"crates/oxyde-mm/src/fl.rs:{line}")
                     for edge in ("nativel -> high", "native -> high") for line in (3, 4)),
             "mutually exclusive module, item and statement targets"),
            (has("prod", "nativel -> high", "a::f", "crates/oxyde-mm/src/nu.rs:2") and not has("prod", "nativel -> high", at="crates/oxyde-mm/src/nu.rs:4"),
             "cfg(unix) is Linux, cfg(not(unix)) is Windows"),
            (has("prod", "nativel -> high", "a::f", "crates/oxyde-mm/src/nu.rs:6"), "cfg(target_family = \"unix\")"),
            (has("prod", "nativel -> high", "a::f", "crates/oxyde-mm/src/dual.rs:4"), "source item of one OS among variants of the same name"),
            (has("prod", "high -> native", "dual::run", both) and has("prod", "high -> nativel", "dual::run", both),
             "reference compiled on both OS to a name defined once per OS"),
            (has("prod", "high -> nativel", "dual::run", linux_only) and not has("prod", "high -> native", at=linux_only),
             "statement-level cfg(target_os) selects the destination variant"),
            (has("prod", "low -> native", "w::Impl", via) and has("prod", "low -> nativel", "l::Impl", via),
             "every cfg variant of a use reached through another module"),
            (has("prod", "high -> native", "w::only", at("crates/oxyde-mm/src/s.rs", "pub fn kept() { crate::w::only(); }")),
             "an item named in a split keeps its crate despite its cfg"),
            (has("prod", "low -> high", "s::shared_default"), "bare function name given to a serde attribute"),
            (has("prod", "low -> high", at="crates/oxyde-aa/src/lib.rs:2"),
             "use of a sibling library sorted after the importing one"),
            (has("prod", "low -> high", "second::Thing", "crates/oxyde-aa/src/lib.rs:2"),
             "a name taken from the glob whose module defines it"),
            (has("prod", "low -> high", "second::Thing", "crates/oxyde-ww/src/entry.rs:3")
             and has("third", "low -> gpui", at="crates/oxyde-ww/src/entry.rs:2"), "program of a member package"),
            (not has("order", sym="C1"), "a change planned in the lot of its source crate is in time"),
            (has("impl", sym="std::fmt::Display for crate::b::Thing"), "foreign trait for a type of another crate"),
            (has("impl", sym="inherent"), "inherent impl outside the crate of its type"),
            (has("third", "low -> gpui"), "forbidden third-party library"),
            (has("third", "low -> exif"), "dependency declared only by a workspace member"),
            (has("unassigned", at="crates/oxyde-mm/extra/u.rs"), "production file without target crate"),
            (any(r[0] == "split" and r[3] == "crates/oxyde-mm/src/s.rs" and r[4] == "forgotten" for r in rows), "split file with an unassigned item"),
            (has("unused", "native -> early"), "allowed edge without use"),
            (has("stray", at="crates/oxyde-mm/src/stray.rs") and not has("stray", at="crates/oxyde-mm/src/allowed.rs"), "file outside the module tree"),
            (has("stale", sym="C2"), "stale change"),
            (has("order", sym="C3"), "bare sibling reference covered by a change planned after its source crate"),
            (has("added"), "covered references absent from the frozen inventory"),
            ("| native → high | 1 | `a::hidden` |" in report, "pub(crate) item used by the windows-only module"),
            ("`b::inner::deep`" in report, "glob re-export resolved through a private module"),
            (code == 1, "--check fails"),
        ]
        run_tree(base, {}, SELF_TEST_CONFIG, "--freeze")
        _, rows, _ = run_tree(base, {}, SELF_TEST_CONFIG)
        expectations.append((not has("added") and not has("removed"), "frozen inventory matches after --freeze"))
        frozen = base / "planned-references.tsv"
        frozen.write_text(frozen.read_text(encoding="utf-8") + "C1\tprod\tsrc/gone.rs\tlow → high : a::Marker\n", encoding="utf-8")
        _, rows, _ = run_tree(base, {}, SELF_TEST_CONFIG)
        expectations.append((has("removed"), "frozen reference that disappeared"))
        code, rows, _ = run_tree(Path(tmp) / "clean", CLEAN_FILES, CLEAN_CONFIG)
        expectations.append((code == 0 and not rows, "clean tree passes"))
        failures = [label for ok, label in expectations if not ok]
    for f in failures:
        print("self-test failed:", f, file=sys.stderr)
    print("self-test:", "ok" if not failures else "FAILED", file=sys.stderr)
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())
